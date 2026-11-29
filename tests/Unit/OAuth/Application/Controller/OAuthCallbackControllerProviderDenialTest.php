<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Controller;

use App\OAuth\Application\Command\HandleOAuthCallbackCommand;
use App\OAuth\Application\Command\HandleOAuthCallbackDeniedCommand;
use App\OAuth\Application\Controller\OAuthCallbackController;
use App\OAuth\Application\DTO\HandleOAuthCallbackResponse;
use App\OAuth\Application\Factory\OAuthCallbackCommandFactory;
use App\OAuth\Application\Factory\OAuthFlowCookieFactory;
use App\OAuth\Application\Factory\SocialLinkRedirectUrlFactory;
use App\OAuth\Domain\Exception\MissingOAuthParametersException;
use App\Shared\Application\Factory\FrontendUrlFactory;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\AuthCookieFactoryInterface;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\HttpFoundation\RedirectResponse;
use Symfony\Component\HttpFoundation\Request;

final class OAuthCallbackControllerProviderDenialTest extends UnitTestCase
{
    private CommandBusInterface&MockObject $commandBus;
    private OAuthCallbackController $controller;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->commandBus = $this->createMock(CommandBusInterface::class);
        $this->controller = new OAuthCallbackController(
            $this->commandBus,
            $this->createMock(AuthCookieFactoryInterface::class),
            new SocialLinkRedirectUrlFactory(
                new FrontendUrlFactory('https://app.example.test'),
                '/settings/social-networks',
            ),
            new OAuthCallbackCommandFactory(),
        );
    }

    public function testADeniedLinkFlowRedirectsToTheFrontendAsCancelled(): void
    {
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->willReturnCallback(static function (HandleOAuthCallbackDeniedCommand $command): void {
                self::assertSame('github', $command->provider);
                self::assertSame('s', $command->state);
                self::assertSame('binding', $command->flowBindingToken);
                $command->setResponse(
                    new HandleOAuthCallbackResponse(false, null, null, null, 'cancelled')
                );
            });

        $response = ($this->controller)('github', $this->request('error=access_denied&state=s'));

        $this->assertInstanceOf(RedirectResponse::class, $response);
        $this->assertSame(
            'https://app.example.test/settings/social-networks?social_link=cancelled&provider=github',
            $response->getTargetUrl()
        );
        $this->assertStringContainsString(
            'no-store',
            (string) $response->headers->get('Cache-Control')
        );
        $this->assertSame('no-cache', $response->headers->get('Pragma'));
    }

    public function testACallbackWithACodeIsNeverTreatedAsDenied(): void
    {
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->willReturnCallback(static function (HandleOAuthCallbackCommand $command): void {
                self::assertSame('c', $command->code);
                $command->setResponse(
                    new HandleOAuthCallbackResponse(false, null, null, null, 'linked')
                );
            });

        ($this->controller)('github', $this->request('code=c&error=x&state=s'));
    }

    public function testNeitherCodeNorErrorIsStillRejected(): void
    {
        $this->commandBus->expects($this->never())->method('dispatch');
        $this->expectException(MissingOAuthParametersException::class);

        ($this->controller)('github', $this->request('state=s'));
    }

    public function testADenialWithoutStateIsStillRejected(): void
    {
        $this->commandBus->expects($this->never())->method('dispatch');
        $this->expectException(MissingOAuthParametersException::class);

        ($this->controller)('github', $this->request('error=access_denied'));
    }

    public function testADenialWithoutTheFlowCookieIsStillRejected(): void
    {
        $this->commandBus->expects($this->never())->method('dispatch');
        $this->expectException(MissingOAuthParametersException::class);

        ($this->controller)('github', $this->request('error=access_denied&state=s', []));
    }

    /**
     * @param array<string, string> $cookies
     */
    private function request(
        string $query,
        array $cookies = [OAuthFlowCookieFactory::COOKIE_NAME => 'binding']
    ): Request {
        return Request::create(
            'https://api.example.test/api/auth/social/github/callback?' . $query,
            'GET',
            [],
            $cookies,
        );
    }
}
