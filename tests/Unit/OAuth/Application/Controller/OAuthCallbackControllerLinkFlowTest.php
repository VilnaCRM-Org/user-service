<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Controller;

use App\OAuth\Application\Command\HandleOAuthCallbackCommand;
use App\OAuth\Application\Controller\OAuthCallbackController;
use App\OAuth\Application\DTO\HandleOAuthCallbackResponse;
use App\OAuth\Application\Factory\OAuthCallbackCommandFactory;
use App\OAuth\Application\Factory\OAuthFlowCookieFactory;
use App\OAuth\Application\Factory\SocialLinkRedirectUrlFactory;
use App\Shared\Application\Factory\FrontendUrlFactory;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\AuthCookieFactoryInterface;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\HttpFoundation\RedirectResponse;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;

final class OAuthCallbackControllerLinkFlowTest extends UnitTestCase
{
    private const SETTINGS_URL = 'https://app.example.test/settings/social-networks';

    private CommandBusInterface&MockObject $commandBus;
    private AuthCookieFactoryInterface&MockObject $authCookieFactory;
    private OAuthCallbackController $controller;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->commandBus = $this->createMock(CommandBusInterface::class);
        $this->authCookieFactory = $this->createMock(AuthCookieFactoryInterface::class);
        $this->controller = new OAuthCallbackController(
            $this->commandBus,
            $this->authCookieFactory,
            new SocialLinkRedirectUrlFactory(
                new FrontendUrlFactory('https://app.example.test'),
                '/settings/social-networks',
            ),
            new OAuthCallbackCommandFactory(),
        );
    }

    public function testLinkFlowRedirectsToTheFrontendWithTheResultCode(): void
    {
        $response = $this->invokeWithResult('linked');

        $this->assertInstanceOf(RedirectResponse::class, $response);
        $this->assertSame(Response::HTTP_FOUND, $response->getStatusCode());
        $this->assertSame(
            self::SETTINGS_URL . '?social_link=linked&provider=github',
            $response->getTargetUrl()
        );
    }

    public function testLinkFlowRedirectCarriesTheRefusalCode(): void
    {
        $response = $this->invokeWithResult('provider_account_already_linked');

        $this->assertInstanceOf(RedirectResponse::class, $response);
        $this->assertSame(
            self::SETTINGS_URL . '?social_link=provider_account_already_linked&provider=github',
            $response->getTargetUrl()
        );
    }

    public function testLinkFlowIssuesNoTokensAndNoCookies(): void
    {
        $this->authCookieFactory->expects($this->never())->method('create');

        $response = $this->invokeWithResult('linked');

        $this->assertCount(0, $response->headers->getCookies());
        $this->assertStringNotContainsString('token', (string) $response->getContent());
        $cacheControl = (string) $response->headers->get('Cache-Control');
        $this->assertStringContainsString('no-store', $cacheControl);
        $this->assertSame('no-cache', $response->headers->get('Pragma'));
    }

    private function invokeWithResult(string $result): Response
    {
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->willReturnCallback(
                static function (HandleOAuthCallbackCommand $command) use ($result) {
                    $command->setResponse(
                        new HandleOAuthCallbackResponse(false, null, null, null, $result)
                    );

                    return null;
                }
            );

        $request = Request::create(
            'https://api.example.test/api/auth/social/github/callback?code=c&state=s',
            'GET',
            [],
            [OAuthFlowCookieFactory::COOKIE_NAME => 'binding'],
        );

        return ($this->controller)('github', $request);
    }
}
