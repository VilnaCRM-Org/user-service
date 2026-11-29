<?php

declare(strict_types=1);

namespace App\Tests\Integration\User\Application\EventSubscriber;

use App\Tests\Integration\User\UserIntegrationTestCase;
use Symfony\Bridge\Twig\Mime\TemplatedEmail;
use Twig\Environment;

final class ConfirmationEmailTemplateTest extends UserIntegrationTestCase
{
    private Environment $twig;
    private string $previousLocale = 'en';

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->twig = $this->container->get('twig');
        $this->previousLocale = $this->container->get('translator')->getLocale();
    }

    #[\Override]
    protected function tearDown(): void
    {
        $this->container->get('translator')->setLocale($this->previousLocale);

        parent::tearDown();
    }

    public function testConfirmationTemplateHoldsButtonAndTextLink(): void
    {
        $url = 'http://localhost:3000/confirm-email?token=a%2Bb&x=1';

        $html = $this->twig->render(
            'email/email_confirmation.html.twig',
            ['confirmationUrl' => $url, 'content' => 'x']
        );

        $text = html_entity_decode($html, ENT_QUOTES | ENT_HTML5, 'UTF-8');
        $escapedUrl = htmlspecialchars($url, ENT_QUOTES);
        $this->assertSame(
            2,
            substr_count($html, 'href="' . $escapedUrl . '"')
        );
        $this->assertStringContainsString('class="button"', $html);
        $this->assertStringContainsString('24 hours', $text);
        $this->assertStringNotContainsString('email_confirmation.', $html);
    }

    public function testConfirmationTemplateIsTranslatedToUkrainian(): void
    {
        $this->container->get('translator')->setLocale('uk');

        $html = $this->twig->render(
            'email/email_confirmation.html.twig',
            ['confirmationUrl' => 'http://x.test/c?token=t']
        );

        $text = html_entity_decode($html, ENT_QUOTES | ENT_HTML5, 'UTF-8');

        $this->assertStringContainsString('24 годин', $text);
        $this->assertStringNotContainsString('24 hours', $text);
    }

    public function testPasswordNotificationTemplateHoldsNoLink(): void
    {
        $html = $this->twig->render(
            'email/confirm.html.twig',
            [
                'content' => 'Your password has been updated',
                'email' => (new TemplatedEmail())->subject('Password updated'),
            ]
        );

        $this->assertStringNotContainsString('<a ', $html);
        $this->assertStringNotContainsString('href=', $html);
    }
}
