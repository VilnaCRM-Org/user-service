<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Controller;

use App\OAuth\Application\Command\StartSocialLinkCommand;
use App\OAuth\Application\Controller\SocialLinkStartController;
use App\OAuth\Application\DTO\InitiateOAuthResponse;
use App\OAuth\Application\Factory\OAuthFlowCookieFactory;
use App\OAuth\Domain\Exception\ProviderAlreadyLinkedException;
use App\Shared\Application\Converter\JsonBodyConverter;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Shared\Domain\ValueObject\Uuid;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\DTO\AuthorizationUserDto;
use App\User\Application\Resolver\CurrentUserIdentityResolver;
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Bundle\SecurityBundle\Security;
use Symfony\Component\HttpFoundation\JsonResponse;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;
use Symfony\Component\Security\Core\Authentication\Token\TokenInterface;
use Symfony\Component\Serializer\Encoder\JsonEncoder;
use Symfony\Component\Serializer\Serializer;

final class SocialLinkStartControllerTest extends UnitTestCase
{
    private const CALLBACK_URI = 'https://api.example.test/api/auth/social/github/callback';
    private CommandBusInterface&MockObject $commandBus;
    private string $userId;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->commandBus = $this->createMock(CommandBusInterface::class);
        $this->userId = $this->faker->uuid();
    }

    public function testReturnsAuthorizationUrlAndFlowCookieWithoutRedirecting(): void
    {
        $authorizationUrl = $this->faker->url();
        $flowBindingToken = $this->faker->sha256();
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->callback($this->answeringWith($authorizationUrl, $flowBindingToken)));

        $response = $this->invoke($this->createController('session-id'));

        $this->assertInstanceOf(JsonResponse::class, $response);
        $this->assertSame(Response::HTTP_OK, $response->getStatusCode());
        $this->assertSame(
            ['authorization_url' => $authorizationUrl],
            json_decode((string) $response->getContent(), true, 512, JSON_THROW_ON_ERROR)
        );
        $this->assertSame('no-cache', $response->headers->get('Pragma'));
        $cookies = $response->headers->getCookies();
        $this->assertCount(1, $cookies);
        $this->assertSame(OAuthFlowCookieFactory::COOKIE_NAME, $cookies[0]->getName());
        $this->assertSame($flowBindingToken, $cookies[0]->getValue());
        $cacheControl = (string) $response->headers->get('Cache-Control');
        $this->assertStringContainsString('no-store', $cacheControl);
    }

    public function testPassesTheTwoFactorCodeOfTheJsonBody(): void
    {
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->callback(
                static function (StartSocialLinkCommand $command): bool {
                    $command->setResponse(new InitiateOAuthResponse('https://x.test', 's', 'b'));

                    return $command->twoFactorCode === '123456';
                }
            ));

        $this->invoke($this->createController('session-id'), '{"twoFactorCode":"123456"}');
    }

    /**
     * @return array<string, array{string}>
     */
    public static function bodiesWithoutACodeProvider(): array
    {
        return [
            'empty' => [''],
            'not json' => ['nope'],
            'json scalar' => ['"123456"'],
            'non string code' => ['{"twoFactorCode":123456}'],
            'no code' => ['{}'],
        ];
    }

    #[DataProvider('bodiesWithoutACodeProvider')]
    public function testBodiesWithoutAStringCodeLeaveTheCodeEmpty(string $body): void
    {
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->callback(
                static function (StartSocialLinkCommand $command): bool {
                    $command->setResponse(new InitiateOAuthResponse('https://x.test', 's', 'b'));

                    return $command->twoFactorCode === null;
                }
            ));

        $this->invoke($this->createController('session-id'), $body);
    }

    public function testPropagatesRefusalsWithoutSettingACookie(): void
    {
        $this->commandBus->method('dispatch')
            ->willThrowException(new ProviderAlreadyLinkedException());

        $this->expectException(ProviderAlreadyLinkedException::class);

        $this->invoke($this->createController('session-id'));
    }

    /**
     * @return array<string, array{string}>
     */
    public static function stepUpMessagesProvider(): array
    {
        return [
            'reauthentication' => ['Re-authentication required.'],
            'two factor code' => ['Two-factor code required.'],
        ];
    }

    #[DataProvider('stepUpMessagesProvider')]
    public function testAnswersAStepUpRefusalWithTheFullProblemDetails(string $message): void
    {
        $this->commandBus->method('dispatch')
            ->willThrowException(new AccessDeniedHttpException($message));

        $response = $this->invoke($this->createController('session-id'));

        $this->assertSame(Response::HTTP_FORBIDDEN, $response->getStatusCode());
        $this->assertSame('application/problem+json', $response->headers->get('Content-Type'));
        $body = json_decode((string) $response->getContent(), true, 512, JSON_THROW_ON_ERROR);
        $this->assertSame('https://tools.ietf.org/html/rfc2616#section-10', $body['type']);
        $this->assertSame('An error occurred', $body['title']);
        $this->assertSame(Response::HTTP_FORBIDDEN, $body['status']);
        $this->assertSame($message, $body['detail']);
        $this->assertSame(['type', 'title', 'status', 'detail'], array_keys($body));
        $this->assertCount(0, $response->headers->getCookies());
    }

    private function answeringWith(string $authorizationUrl, string $flowBindingToken): \Closure
    {
        return function (StartSocialLinkCommand $command) use (
            $authorizationUrl,
            $flowBindingToken
        ): bool {
            $command->setResponse(new InitiateOAuthResponse(
                $authorizationUrl,
                $this->faker->sha256(),
                $flowBindingToken,
            ));

            return $command->provider === 'github'
                && $command->userId === $this->userId
                && $command->sessionId === 'session-id'
                && $command->redirectUri === self::CALLBACK_URI;
        };
    }

    private function invoke(SocialLinkStartController $controller, string $body = ''): Response
    {
        $url = 'https://api.example.test/api/social-identities/github/link';

        return $controller('github', Request::create($url, 'POST', [], [], [], [], $body));
    }

    private function createController(string $sessionId): SocialLinkStartController
    {
        $user = new AuthorizationUserDto(
            $this->faker->safeEmail(),
            $this->faker->name(),
            $this->faker->password(),
            new Uuid($this->userId),
            true
        );
        $token = $this->createMock(TokenInterface::class);
        $token->method('getAttribute')->with('sid')->willReturn($sessionId);
        $security = $this->createMock(Security::class);
        $security->method('getUser')->willReturn($user);
        $security->method('getToken')->willReturn($token);

        return new SocialLinkStartController(
            $this->commandBus,
            new OAuthFlowCookieFactory(),
            new CurrentUserIdentityResolver($security),
            new JsonBodyConverter(new Serializer([], [new JsonEncoder()])),
        );
    }
}
