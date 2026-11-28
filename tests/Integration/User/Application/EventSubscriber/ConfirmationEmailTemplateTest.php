<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Application\EventSubscriber;

use App\Tests\Integration\User\UserIntegrationTestCase;
use Twig\Environment;

final class ConfirmationEmailTemplateTest extends UserIntegrationTestCase
{
    private Environment $twig;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->twig = $this->container->get('twig');
    }

    public function testConfirmationTemplateHoldsButtonAndTextLink(): void
    {
        $url = 'http://localhost:3000/confirm-email?token=a%2Bb&x=1';

        $html = $this->twig->render(
            'email/email_confirmation.html.twig',
            ['token' => 'a+b', 'confirmationUrl' => $url, 'content' => 'x']
        );

        $escapedUrl = htmlspecialchars($url, ENT_QUOTES);
        $this->assertSame(
            2,
            substr_count($html, 'href="' . $escapedUrl . '"')
        );
        $this->assertStringContainsString('class="button"', $html);
        $this->assertStringContainsString('24 hours', $html);
        $this->assertStringNotContainsString('email_confirmation.', $html);
    }

    public function testConfirmationTemplateIsTranslatedToUkrainian(): void
    {
        $this->container->get('translator')->setLocale('uk');

        $html = $this->twig->render(
            'email/email_confirmation.html.twig',
            ['token' => 't', 'confirmationUrl' => 'http://x.test/c?token=t']
        );

        $this->assertStringContainsString('24 годин', $html);
        $this->assertStringNotContainsString('24 hours', $html);
    }

    public function testPasswordNotificationTemplateHoldsNoLink(): void
    {
        $html = $this->twig->render(
            'email/confirm.html.twig',
            ['content' => 'Your password has been updated']
        );

        $this->assertStringNotContainsString('<a ', $html);
        $this->assertStringNotContainsString('href=', $html);
    }
}
