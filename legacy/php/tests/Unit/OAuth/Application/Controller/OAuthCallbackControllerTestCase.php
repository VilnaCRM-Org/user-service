<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Controller;

use App\OAuth\Application\Controller\OAuthCallbackController;
use App\OAuth\Application\Factory\OAuthCallbackCommandFactory;
use App\OAuth\Application\Factory\SocialLinkRedirectUrlFactory;
use App\Shared\Application\Factory\FrontendUrlFactory;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\AuthCookieFactoryInterface;
use PHPUnit\Framework\MockObject\MockObject;

abstract class OAuthCallbackControllerTestCase extends UnitTestCase
{
    protected CommandBusInterface&MockObject $commandBus;
    protected AuthCookieFactoryInterface&MockObject $authCookieFactory;
    protected OAuthCallbackController $controller;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->commandBus = $this->createMock(CommandBusInterface::class);
        $this->authCookieFactory = $this->createMock(
            AuthCookieFactoryInterface::class
        );

        $this->controller = new OAuthCallbackController(
            $this->commandBus,
            $this->authCookieFactory,
            new SocialLinkRedirectUrlFactory(
                new FrontendUrlFactory($this->frontendUrl()),
                '/settings/social-networks',
            ),
            new OAuthCallbackCommandFactory(),
        );
    }

    protected function frontendUrl(): string
    {
        return 'https://app.example.test';
    }
}
